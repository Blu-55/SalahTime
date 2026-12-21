//! File-system locations owned by the shell layer.
//!
//! The data root stays `%LocalAppData%\SalahTray` so upgrades from the original WPF build keep
//! `settings.json`, `today.json` and imported sounds.

use std::path::PathBuf;

/// `%LocalAppData%\SalahTray` (falls back to `<exe dir>\data` when the variable is missing).
pub fn data_root() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) if !base.is_empty() => PathBuf::from(base).join("SalahTray"),
        _ => exe_dir().join("data"),
    }
}

pub fn settings_file() -> PathBuf {
    data_root().join("settings.json")
}

pub fn cache_file() -> PathBuf {
    data_root().join("today.json")
}

pub fn audio_dir() -> PathBuf {
    data_root().join("audio")
}

pub fn log_file() -> PathBuf {
    data_root().join("logs").join("salah.log")
}

/// Directory that contains the running executable.
pub fn exe_dir() -> PathBuf {
    executable_path()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Full path of the running executable (`Environment.ProcessPath` equivalent).
pub fn executable_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("SalahTime.exe"))
}

/// Built-in notification chime shipped next to the executable in `Audio\chime.wav`.
pub fn built_in_chime_file() -> PathBuf {
    exe_dir().join("Audio").join("chime.wav")
}

/// Creates the data root and the audio folder. Errors are ignored (the app still runs).
pub fn ensure_created() {
    let _ = std::fs::create_dir_all(data_root());
    let _ = std::fs::create_dir_all(audio_dir());
}
