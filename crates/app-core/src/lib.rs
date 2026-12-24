//! Headless application logic: daily schedule orchestration, providers, location search, planner,
//! scheduler policy, audio policy and app metadata.
//!
//! This crate must not import Win32, GUI, tray or audio-device APIs. Side effects are injected
//! through traits or requests so every policy can be tested without a desktop.

pub mod aladhan;
pub mod audio;
pub mod cancel;
pub mod comparison;
pub mod daily;
pub mod diary;
pub mod doctor;
pub mod error_keys;
pub mod hijri;
pub mod imports;
pub mod info;
pub mod location;
pub mod offline;
pub mod personal;
pub mod planner;
pub mod playground;
pub mod privacy;
pub mod provider;
pub mod reminders;
pub mod scheduler;
pub mod seasonal;
pub mod storage;
pub mod trust;
pub mod watchdog;

pub use cancel::CancelToken;
pub use error_keys::ErrorKeys;
pub use provider::{PrayerTimeProvider, ProviderRequest};
