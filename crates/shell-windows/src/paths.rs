//! File-system locations owned by the shell layer.
//!
//! The data root is `%LocalAppData%\SalahTime`. Early versions (and the original WPF build)
//! stored everything under `%LocalAppData%\SalahTray`; the first launch after the rename moves
//! that folder so existing settings, cache and imported sounds carry over.

use std::path::PathBuf;

/// Current per-user data folder name.
pub const DATA_DIR_NAME: &str = "SalahTime";
/// Folder used before the app was renamed; migrated once into [`DATA_DIR_NAME`].
const LEGACY_DATA_DIR_NAME: &str = "SalahTray";

/// `%LocalAppData%\SalahTime` (falls back to `<exe dir>\data` when the variable is missing).
pub fn data_root() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) if !base.is_empty() => PathBuf::from(base).join(DATA_DIR_NAME),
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

/// Creates the data root and the audio folder, migrating the pre-rename folder first.
/// Errors are ignored (the app still runs).
pub fn ensure_created() {
    migrate_legacy_data_root();
    let _ = std::fs::create_dir_all(data_root());
    let _ = std::fs::create_dir_all(audio_dir());
}

/// Moves `%LocalAppData%\SalahTray` to `%LocalAppData%\SalahTime` once, when the new folder does
/// not exist yet. Falls back to copying when a plain rename fails (different volume, locked file).
fn migrate_legacy_data_root() {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    if base.is_empty() {
        return;
    }
    let base = PathBuf::from(base);
    let legacy = base.join(LEGACY_DATA_DIR_NAME);
    let root = base.join(DATA_DIR_NAME);
    if !legacy.is_dir() || root.exists() {
        return;
    }
    if std::fs::rename(&legacy, &root).is_err() {
        copy_tree(&legacy, &root);
    }
}

/// Recursively copies `from` into `to`, used when the legacy folder cannot be renamed.
fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
    if std::fs::create_dir_all(to).is_err() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(from) else {
        return;
    };
    for entry in entries.flatten() {
        let source = entry.path();
        let target = to.join(entry.file_name());
        if source.is_dir() {
            copy_tree(&source, &target);
        } else {
            let _ = std::fs::copy(&source, &target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_tree_mirrors_the_legacy_layout() {
        let base = std::env::temp_dir().join(format!("salahtime-paths-{}", std::process::id()));
        let from = base.join("SalahTray");
        let to = base.join("SalahTime");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(from.join("audio")).unwrap();
        std::fs::create_dir_all(from.join("logs")).unwrap();
        std::fs::write(from.join("settings.json"), b"{}").unwrap();
        std::fs::write(from.join("audio").join("adhan.mp3"), b"id3").unwrap();
        std::fs::write(from.join("logs").join("salah.log"), b"log").unwrap();

        copy_tree(&from, &to);

        assert_eq!(std::fs::read(to.join("settings.json")).unwrap(), b"{}");
        assert_eq!(
            std::fs::read(to.join("audio").join("adhan.mp3")).unwrap(),
            b"id3"
        );
        assert_eq!(
            std::fs::read(to.join("logs").join("salah.log")).unwrap(),
            b"log"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
