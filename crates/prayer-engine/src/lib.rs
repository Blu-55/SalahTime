//! Headless prayer-time engine: domain types, astronomical calculation, time zones, formatting.
//!
//! No Win32, GUI, tray, audio or network code lives in this crate.

pub mod calculator;
pub mod format;
pub mod method;
pub mod schedule;
pub mod types;
pub mod tz;

pub use calculator::{CalculatedPrayerTimes, calculate, calculate_timings};
pub use format::{
    format_countdown, format_countdown_between, format_countdown_compact, format_countdown_seconds,
    format_date_time, format_time,
};
pub use method::{MethodCatalog, MethodParameters};
pub use schedule::{DailySchedule, ProviderResult, ProviderTimings, ScheduleResult};
pub use types::{
    AsrSchool, CalculationMethod, HighLatitudeRule, Lang, LocationSelection, NextPrayerDisplay,
    PrayerName, ScheduleOrigin, SoundChoice, TaskbarSide, TaskbarStripPlacement, TaskbarWidgetStyle,
    TimeFormatPreference,
};
pub use tz::{Tz, find as find_timezone, is_valid as is_valid_timezone};
