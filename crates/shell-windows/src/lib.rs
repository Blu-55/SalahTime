//! Win32 shell integration: paths, logging, single instance, startup entry, tray icon,
//! tray menu, shell timers and native notifications.

pub mod dialog;
pub mod files;
pub mod icon;
pub mod links;
pub mod log;
pub mod menu;
pub mod notifications;
pub mod paths;
pub mod single_instance;
pub mod startup;
pub mod system;
pub mod timer;
pub mod tray;
pub mod wake;

pub use paths::{
    audio_dir, built_in_chime_file, cache_file, data_root, ensure_created, exe_dir,
    executable_path, log_file, settings_file,
};
