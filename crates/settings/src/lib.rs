//! Persistent settings, validation, migration and the daily schedule cache.
//!
//! Pure headless code: no file-system locations are hard-coded here; callers pass the path.

pub mod app_settings;
pub mod cache;
pub mod service;
pub mod theme;

pub use app_settings::{AppSettings, PrayerAdjustments, PrayerAdjustmentsError};
pub use cache::{DailyTimesCache, DailyTimesCacheError};
pub use service::SettingsService;
pub use theme::ThemeCatalog;
