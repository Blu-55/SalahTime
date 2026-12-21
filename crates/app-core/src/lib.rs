//! Headless application logic: daily schedule orchestration, providers, location search, planner,
//! scheduler policy, audio policy and app metadata.
//!
//! This crate must not import Win32, GUI, tray or audio-device APIs. Side effects are injected
//! through traits or requests so every policy can be tested without a desktop.

pub mod aladhan;
pub mod audio;
pub mod cancel;
pub mod daily;
pub mod error_keys;
pub mod info;
pub mod location;
pub mod offline;
pub mod planner;
pub mod provider;
pub mod scheduler;

pub use cancel::CancelToken;
pub use error_keys::ErrorKeys;
pub use provider::{PrayerTimeProvider, ProviderRequest};
