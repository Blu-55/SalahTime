//! Headless prayer-time engine: domain types, astronomical calculation, time zones, formatting.
//!
//! No Win32, GUI, tray, audio or network code lives in this crate.

pub mod advanced;
pub mod calculator;
pub mod format;
pub mod method;
pub mod schedule;
pub mod types;
pub mod tz;

pub use advanced::{
    BoundaryDecision, CalcError, CalcRequest, CalcWarning, DetailedCalculation, ENGINE_VERSION,
    HighLatitudeTrace, IshaRule, MethodSpec, PrayerTimeDetail, PrayerTrace, RawSolution,
    RoundingPolicy, all_method_specs, calculate_detailed, method_spec,
};
pub use calculator::{CalculatedPrayerTimes, calculate, calculate_timings};
pub use format::{
    format_countdown, format_countdown_between, format_countdown_compact, format_countdown_seconds,
    format_date_time, format_time, localize_digits,
};
pub use method::{MethodCatalog, MethodParameters};
pub use schedule::{DailySchedule, ProviderResult, ProviderTimings, ScheduleResult};
pub use types::{
    AsrSchool, CalculationMethod, HighLatitudeRule, Lang, LocationSelection, NextPrayerDisplay,
    NumeralStyle, PrayerName, ScheduleOrigin, SoundChoice, TaskbarClickAction, TaskbarSide,
    TaskbarStripPlacement, TaskbarTemplate, TaskbarWidgetStyle, TimeFormatPreference, WeekStartsOn,
};
pub use tz::{Tz, find as find_timezone, is_valid as is_valid_timezone};
